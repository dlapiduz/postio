import Foundation
import PostioFFI
import SwiftUI

/// The field is AppKit's (`FormatPickerPopover`): keys are its own `NSResponder` overrides.
public struct FormatPickerView<Field: View>: View {
    let model: FormatPickerModel
    let field: Field
    let onCommand: (String) -> Void

    public init(
        model: FormatPickerModel, onCommand: @escaping (String) -> Void,
        @ViewBuilder field: () -> Field
    ) {
        self.model = model
        self.onCommand = onCommand
        self.field = field()
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            if Field.self != EmptyView.self {
                field
                    .frame(height: PickerMetrics.field)
                    .padding(.horizontal, 8)
                    .padding(.bottom, 6)
            }
            rows
            if let empty = model.empty {
                Text(empty)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 16)
                    .frame(maxWidth: .infinity, minHeight: PickerMetrics.row, alignment: .leading)
            }
        }
        .frame(width: PickerMetrics.width)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(model.title)
    }

    private var header: some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(model.title)
                .font(.system(size: 13.5, weight: .bold))
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            Text(model.actsOn)
                .font(.system(size: 12.5))
                .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 16)
        .padding(.top, 14)
        .padding(.bottom, 8)
    }

    @ViewBuilder
    private var rows: some View {
        if !model.groups.isEmpty {
            ScrollView(.vertical) {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(model.groups, id: \.title) { group in
                        if !group.title.isEmpty {
                            Text(group.title)
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 16)
                                .frame(height: PickerMetrics.section, alignment: .bottom)
                                .accessibilityAddTraits(.isHeader)
                        }
                        ForEach(group.rows, id: \.command) { row in
                            let index = model.rows.firstIndex(where: { $0.command == row.command })
                            FormatPickerRowView(
                                row: row, cap: model.cap(for: row.command),
                                highlighted: index == model.highlighted)
                                .onTapGesture {
                                    if let index, let command = model.choose(index) { onCommand(command) }
                                }
                        }
                    }
                }
                .padding(.vertical, 4)
            }
            .frame(maxHeight: PickerMetrics.rowsCap)
        }
    }
}

private struct FormatPickerRowView: View {
    let row: FormatRowFfi
    let cap: String?
    let highlighted: Bool

    var body: some View {
        HStack(spacing: 8) {
            Text(row.title)
                .font(.system(size: 14))
                .foregroundStyle(row.unavailable == nil ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
            if row.inForce {
                Image(systemName: "checkmark").font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.tint)
            }
            Spacer(minLength: 12)
            if let sequence = row.sequence {
                Text(sequence)
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(.secondary)
            }
            Text(cap ?? "")
                .font(.system(size: 10, design: .monospaced))
                .foregroundStyle(.tertiary)
                .frame(width: 32, alignment: .trailing)
        }
        .lineLimit(1)
        .padding(.horizontal, 6)
        .frame(height: PickerMetrics.row)
        .background(
            RoundedRectangle(cornerRadius: 6)
                .fill(highlighted ? AnyShapeStyle(.tint.opacity(0.10)) : AnyShapeStyle(.clear))
        )
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityLabel(row.unavailable ?? row.title)
        .accessibilityAddTraits(highlighted ? [.isSelected, .isButton] : .isButton)
    }
}
