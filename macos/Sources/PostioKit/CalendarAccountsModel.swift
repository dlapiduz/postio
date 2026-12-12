import Observation
import PostioFFI
import SwiftUI

public protocol CalendarAccountsEngine: AnyObject {
    func focusCalendarAccountsOpened(_ account: Int64?)
    func focusCalendarAccountsClosed()
    func focusCalendarAccountPicked(_ index: UInt32)
    func focusCalendarAccountTyped(_ field: OfferFieldFfi, _ text: String)
    func focusCalendarAccountConnect()
    func focusCalendarAccountAction(_ action: OfferActionFfi)
}

extension PostioSession: CalendarAccountsEngine {}

/// Turning on a mail account's calendars (screen 08). Every word, row and refusal is
/// `postio_ui::calendar::accounts`'s; this holds what was last said and reports what was pressed.
@MainActor
@Observable
public final class CalendarAccountsModel {
    public enum Place: Equatable, Sendable { case calendar, settings }

    public private(set) var view: AddCalendarAccountFfi?
    /// Where it was asked for, so the window that asked is the one that shows it.
    public private(set) var place: Place = .calendar

    @ObservationIgnored private let engine: CalendarAccountsEngine

    public init(engine: CalendarAccountsEngine) {
        self.engine = engine
    }

    public func shown(in asked: Place) -> AddCalendarAccountFfi? {
        place == asked ? view : nil
    }

    @discardableResult
    public func apply(_ event: UiEvent) -> Bool {
        guard case let .focusAddCalendarAccount(said) = event else { return false }
        view = said
        return true
    }

    public func open(_ account: Int64?, from asked: Place) {
        place = asked
        engine.focusCalendarAccountsOpened(account)
    }

    public func close() {
        guard view != nil else { return }
        view = nil
        engine.focusCalendarAccountsClosed()
    }

    public func pick(_ index: UInt32) {
        guard view != nil else { return }
        engine.focusCalendarAccountPicked(index)
    }

    public func typed(_ field: OfferFieldFfi, _ text: String) {
        guard view != nil else { return }
        engine.focusCalendarAccountTyped(field, text)
    }

    public func connect() {
        guard let view, view.connect != nil, !view.busy else { return }
        engine.focusCalendarAccountConnect()
    }

    public func act(_ action: OfferActionFfi) {
        guard view != nil else { return }
        engine.focusCalendarAccountAction(action)
    }
}

public struct AddCalendarAccountCard: View {
    let model: CalendarAccountsModel
    let view: AddCalendarAccountFfi

    /// What is in the fields: the controller keeps what was typed and says it back only when the
    /// row changes, so a keystroke is not redrawn from under the caret.
    @State private var typed: [OfferFieldFfi: String] = [:]
    @State private var typedFor: UInt32?
    @FocusState private var focused: OfferFieldFfi?

    public init(model: CalendarAccountsModel, view: AddCalendarAccountFfi) {
        self.model = model
        self.view = view
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text(view.title).font(.system(size: 15, weight: .bold))
                Text(view.lede).font(.system(size: 12)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            VStack(spacing: 0) {
                ForEach(Array(view.rows.enumerated()), id: \.offset) { index, row in
                    rowView(row, at: UInt32(index))
                    if index != view.rows.count - 1 { Divider() }
                }
            }
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.separator))
            if !view.fields.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(Array(view.fields.enumerated()), id: \.offset) { _, field in
                        fieldView(field)
                    }
                }
            }
            if let syncs = view.syncs {
                Text(syncs).font(.system(size: 11.5)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            if let error = view.error {
                Text(error).font(.system(size: 12)).foregroundStyle(.red)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack(spacing: 8) {
                Text(view.footer).font(.system(size: 11)).foregroundStyle(.tertiary)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 8)
                if view.busy { ProgressView().controlSize(.small) }
                HintButton(
                    FocusHintFfi(key: view.cancelKey ?? "Escape", label: "cancel", command: "back"),
                    style: .card
                ) { _ in model.close() }
                if let connect = view.connect {
                    HintButton(
                        FocusHintFfi(key: view.connectKey ?? "Return", label: connect, command: "save_event"),
                        style: .primary
                    ) { _ in model.connect() }
                    .disabled(view.busy)
                }
            }
        }
        .padding(18)
        .frame(width: 520, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color(nsColor: .windowBackgroundColor)))
        .shadow(radius: 12, y: 4)
        .onExitCommand { model.close() }
        .onAppear { adopt() }
        .onChange(of: view.selected) { _, _ in adopt() }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(view.title)
    }

    private func adopt() {
        guard typedFor != view.selected else { return }
        typedFor = view.selected
        typed = Dictionary(uniqueKeysWithValues: view.fields.map { ($0.field, $0.value) })
        focused = view.fields.first(where: { $0.value.isEmpty })?.field ?? view.fields.first?.field
    }

    private func rowView(_ row: OfferRowFfi, at index: UInt32) -> some View {
        let selected = index == view.selected
        return HStack(spacing: 10) {
            Text(row.badge)
                .font(.system(size: 12, weight: .bold))
                .frame(width: 26, height: 26)
                .background(RoundedRectangle(cornerRadius: 6).fill(.quaternary))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                Text(row.title).font(.system(size: 12.5, weight: .medium))
                Text(row.detail).font(.system(size: 11)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            if !row.said.isEmpty {
                Text(row.said).font(.system(size: 11)).foregroundStyle(.secondary)
            }
            if let action = row.action, let label = row.actionLabel {
                Button(label) { model.act(action) }.controlSize(.small)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(selected ? Color.accentColor.opacity(0.14) : .clear)
        .contentShape(Rectangle())
        .onTapGesture { model.pick(index) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
    }

    @ViewBuilder
    private func fieldView(_ field: OfferFieldViewFfi) -> some View {
        let text = Binding(
            get: { typed[field.field] ?? field.value },
            set: {
                typed[field.field] = $0
                model.typed(field.field, $0)
            })
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Text(field.label).font(.system(size: 12)).foregroundStyle(.secondary)
                    .frame(width: 110, alignment: .trailing)
                Group {
                    if field.field == .password {
                        SecureField(field.placeholder, text: text)
                    } else {
                        TextField(field.placeholder, text: text)
                    }
                }
                .textFieldStyle(.roundedBorder)
                .focused($focused, equals: field.field)
                .onSubmit { model.connect() }
                .accessibilityLabel(field.label)
            }
            if let help = field.help {
                Text(help).font(.system(size: 11)).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.leading, 120)
            }
        }
    }
}
