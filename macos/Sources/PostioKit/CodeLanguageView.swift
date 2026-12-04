import Foundation
import PostioFFI
import SwiftUI

/// The field is AppKit's (`CodeLanguagePopover`): keys are its own `NSResponder` overrides.
public struct CodeLanguageView<Field: View>: View {
    let model: CodeLanguagePickerModel
    let field: Field

    public init(model: CodeLanguagePickerModel, @ViewBuilder field: () -> Field) {
        self.model = model
        self.field = field()
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            field
                .frame(height: PickerMetrics.field)
                .padding(.horizontal, 8)
                .padding(.bottom, 6)
            rows
            Divider()
            Text(model.refusal ?? (model.rows.isEmpty ? model.words.noneYet : ""))
                .font(.system(size: 12))
                .foregroundStyle(model.refusal == nil ? AnyShapeStyle(.secondary) : AnyShapeStyle(.red))
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .frame(width: PickerMetrics.width)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(model.words.title)
    }

    private var header: some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(model.words.title)
                .font(.system(size: 13.5, weight: .bold))
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
            Text(model.words.actsOn)
                .font(.system(size: 12.5))
                .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 16)
        .padding(.top, 14)
        .padding(.bottom, 8)
    }

    @ViewBuilder
    private var rows: some View {
        if !model.rows.isEmpty {
            LazyVStack(alignment: .leading, spacing: 0) {
                ForEach(Array(model.rows.enumerated()), id: \.offset) { index, name in
                    HStack(spacing: 0) {
                        Text(name).font(.system(size: 14))
                        Spacer(minLength: 12)
                        Text("\(index + 1)")
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.tertiary)
                            .frame(width: 26, alignment: .trailing)
                    }
                    .padding(.horizontal, 6)
                    .frame(height: PickerMetrics.row)
                    .background(
                        RoundedRectangle(cornerRadius: 6)
                            .fill(model.highlighted == index ? AnyShapeStyle(.tint.opacity(0.10)) : AnyShapeStyle(.clear))
                    )
                    .contentShape(Rectangle())
                    .onTapGesture { model.choose(index) }
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(model.highlighted == index ? [.isSelected, .isButton] : .isButton)
                }
            }
            .padding(.vertical, 4)
        }
    }
}
