import PostioFFI
import SwiftUI

public struct EventEditorCardView: View {
    let model: CalendarModel
    let view: EventEditorFfi

    @FocusState private var focusedField: EditorFieldFfi?

    public init(model: CalendarModel, view: EventEditorFfi) {
        self.model = model
        self.view = view
    }

    private var order: [EditorFieldFfi] { view.fields.map(\.field) }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(view.heading).font(.system(size: 13, weight: .bold))
                Spacer(minLength: 8)
                Button { model.run("back") } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Close")
            }
            ForEach(view.fields, id: \.field) { value in
                fieldRow(value)
            }
            Text(view.when).font(.system(size: 11.5))
                .foregroundStyle(view.whenIsError ? .red : .secondary)
            if !view.scopes.isEmpty, let scope = view.scope {
                scopeRow(scope)
            }
            if let guests = view.guests {
                Toggle(
                    guests.said,
                    isOn: Binding(get: { guests.on }, set: { model.editorTellGuests($0) })
                )
                .toggleStyle(.switch)
                .font(.system(size: 11.5))
            }
            if !view.suggestions.isEmpty {
                Text(editorFreeSaid(suggestions: view.suggestions))
                    .font(.system(size: 11.5)).foregroundStyle(.secondary)
            }
            if let error = view.error {
                Text(error).font(.system(size: 11.5)).foregroundStyle(.red)
            }
            if !view.keys.isEmpty {
                HStack(spacing: 10) {
                    ForEach(Array(view.keys.enumerated()), id: \.offset) { _, hint in
                        HStack(spacing: 5) {
                            if let cap = KeyCapSpelling.cap(hint.key) { KeyCap(cap) }
                            Text(hint.label).font(.system(size: 11)).foregroundStyle(.tertiary)
                        }
                    }
                }
            }
        }
        .padding(16)
        .frame(width: 440)
        .background(RoundedRectangle(cornerRadius: 12).fill(Color(nsColor: .windowBackgroundColor)))
        .shadow(radius: 12, y: 4)
        .onAppear { focusedField = order.first }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(view.heading)
    }

    private func fieldRow(_ value: EditorFieldValueFfi) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(editorFieldLabel(field: value.field)).font(.system(size: 11.5))
                .foregroundStyle(.secondary).frame(width: 56, alignment: .trailing)
            if value.field == .notes {
                TextEditor(text: Binding(
                    get: { value.text }, set: { model.editorTyped(value.field, $0) }))
                    .font(.system(size: 13))
                    .frame(height: 60)
                    .focused($focusedField, equals: value.field)
            } else {
                TextField(
                    editorFieldPlaceholder(field: value.field),
                    text: Binding(get: { value.text }, set: { model.editorTyped(value.field, $0) })
                )
                .textFieldStyle(.plain)
                .font(.system(size: 13))
                .focused($focusedField, equals: value.field)
                .onSubmit { model.run("save_event") }
            }
        }
        .onKeyPress { press in
            guard press.key == .tab else { return .ignored }
            if !view.suggestions.isEmpty {
                model.editorNextOffer()
            } else {
                advance(by: press.modifiers.contains(.shift) ? -1 : 1)
            }
            return .handled
        }
        .onExitCommand { model.run("back") }
    }

    private func scopeRow(_ current: EditScopeFfi) -> some View {
        HStack(spacing: 2) {
            ForEach(view.scopes, id: \.scope) { choice in
                Button { model.editorScope(choice.scope) } label: {
                    Text(editorScopeLabel(scope: choice.scope))
                        .font(.system(size: 12, weight: choice.scope == current ? .bold : .medium))
                        .padding(.horizontal, 9).frame(height: 24)
                        .background(
                            RoundedRectangle(cornerRadius: 5)
                                .fill(choice.scope == current ? AnyShapeStyle(Color(nsColor: .controlBackgroundColor)) : AnyShapeStyle(.clear)))
                }
                .buttonStyle(.plain)
                .help(view.scopes.first { $0.scope == choice.scope }?.sentence ?? "")
                .accessibilityAddTraits(choice.scope == current ? [.isSelected, .isButton] : .isButton)
            }
        }
        .padding(2)
        .background(RoundedRectangle(cornerRadius: 7).fill(.quaternary))
    }

    private func advance(by step: Int) {
        guard !order.isEmpty else { return }
        guard let at = focusedField.flatMap({ order.firstIndex(of: $0) }) else {
            focusedField = order.first
            return
        }
        focusedField = order[(at + step + order.count) % order.count]
    }
}
