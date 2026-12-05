import PostioFFI
import SwiftUI

public struct SectionControl: View {
    let tabs: [SectionTabFfi]
    let run: (String) -> Void

    public init(tabs: [SectionTabFfi], run: @escaping (String) -> Void) {
        self.tabs = tabs
        self.run = run
    }

    static var segmentHeight: CGFloat { ToolbarGlass.isDrawn ? 28 : 24 }
    static var trackInset: CGFloat { ToolbarGlass.isDrawn ? 4 : 2 }
    static var segmentRadius: CGFloat { ToolbarGlass.isDrawn ? segmentHeight / 2 : 6 }
    static var drawsTrack: Bool { !ToolbarGlass.isDrawn }
    /// On glass the selection is a tint over the capsule, as macOS draws its own segmented control.
    static var selectedFill: NSColor { ToolbarGlass.isDrawn ? .systemFill : .controlBackgroundColor }
    static var selectedShadow: Double { ToolbarGlass.isDrawn ? 0 : 0.15 }

    public var body: some View {
        HStack(spacing: 2) {
            ForEach(Array(tabs.enumerated()), id: \.offset) { _, tab in
                Button { run(tab.command) } label: {
                    HStack(spacing: 6) {
                        Text(tab.label)
                            .font(.system(size: 12.5, weight: tab.selected ? .semibold : .regular))
                        if let cap = KeyCapSpelling.cap(tab.key) {
                            Text(cap)
                                .font(.system(size: 10.5))
                                .foregroundStyle(.secondary)
                        }
                    }
                    .padding(.horizontal, 12)
                    .frame(height: Self.segmentHeight)
                    .background(
                        RoundedRectangle(cornerRadius: Self.segmentRadius, style: .continuous)
                            .fill(tab.selected ? Color(nsColor: Self.selectedFill) : .clear)
                            .shadow(color: .black.opacity(tab.selected ? Self.selectedShadow : 0), radius: 1, y: 0.5)
                    )
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(tab.label)
                .accessibilityAddTraits(tab.selected ? [.isSelected, .isButton] : .isButton)
            }
        }
        .padding(Self.trackInset)
        .background(RoundedRectangle(cornerRadius: 8).fill(Self.drawsTrack ? AnyShapeStyle(.quaternary) : AnyShapeStyle(.clear)))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Sections")
    }
}
