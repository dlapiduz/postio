import SwiftUI

extension View {
    public func pageOverlay<Page: View>(@ViewBuilder _ page: () -> Page?) -> some View {
        let cover = page()
        return ZStack {
            // Keep the list's cursor and scroll position without exposing
            // obscured actions to clicks or assistive technology.
            self.coveredByPanel(cover != nil)
            cover
        }
    }

    @ViewBuilder
    func coveredByPanel(_ covered: Bool) -> some View {
        let base = allowsHitTesting(!covered)
        // Explicitly unhiding a parent reveals controls underneath earlier
        // panels. On Sonoma each layer needs its own accessibility group.
        if #available(macOS 15, *) {
            base.accessibilityHidden(true, isEnabled: covered)
        } else {
            base.accessibilityElement(children: .contain).accessibilityHidden(covered)
        }
    }
}

public struct FocusDefaultButton: View {
    let title: String
    let symbol: String?
    let cap: String?
    let action: () -> Void

    public init(_ title: String, symbol: String? = nil, cap: String?, action: @escaping () -> Void) {
        self.title = title
        self.symbol = symbol
        self.cap = cap
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            HStack(spacing: 7) {
                if let symbol { Image(systemName: symbol).accessibilityHidden(true) }
                Text(title).font(.system(size: 13.5, weight: .bold))
                if let cap { FilledKeyCap(cap) }
            }
            .foregroundStyle(.background)
            .padding(.horizontal, 12)
            .frame(height: 30)
            .background(RoundedRectangle(cornerRadius: 7).fill(.primary))
            .contentShape(RoundedRectangle(cornerRadius: 7))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(cap.map { "\(title), key \($0)" } ?? title)
    }
}

public struct FocusVerbButton: View {
    let title: String
    let cap: String?
    let bold: Bool
    let action: () -> Void

    public init(_ title: String, cap: String?, bold: Bool = true, action: @escaping () -> Void) {
        self.title = title
        self.cap = cap
        self.bold = bold
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Text(title).font(.system(size: 13.5, weight: bold ? .semibold : .regular))
                if let cap { KeyCap(cap) }
            }
            .foregroundStyle(.primary)
            .padding(.horizontal, 8)
            .frame(height: 28)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(cap.map { "\(title), key \($0)" } ?? title)
    }
}

public struct FilledKeyCap: View {
    let text: String

    public init(_ text: String) {
        self.text = text
    }

    public var body: some View {
        Text(text)
            .font(.system(size: KeyCapMetrics.fontSize, design: .monospaced))
            .foregroundStyle(.background.opacity(0.85))
            .lineLimit(1)
            .padding(.horizontal, KeyCapMetrics.padding)
            .frame(minWidth: KeyCapMetrics.minWidth, minHeight: KeyCapMetrics.height,
                   maxHeight: KeyCapMetrics.height)
            .background(
                RoundedRectangle(cornerRadius: KeyCapMetrics.radius).fill(.background.opacity(0.14))
            )
            .overlay(
                RoundedRectangle(cornerRadius: KeyCapMetrics.radius)
                    .strokeBorder(.background.opacity(0.35), lineWidth: KeyCapMetrics.outline)
            )
            .accessibilityHidden(true)
    }
}

public struct FocusHintRow: View {
    public struct Hint: Equatable, Identifiable {
        public let cap: String
        public let label: String
        public var id: String { cap + label }

        public init(cap: String, label: String) {
            self.cap = cap
            self.label = label
        }
    }

    let hints: [Hint]

    public init(_ hints: [Hint]) {
        self.hints = hints
    }

    var fitting: some View {
        ViewThatFits(in: .horizontal) {
            self.fixedSize()
            FocusHintRow(Array(hints.prefix(5))).fixedSize()
            FocusHintRow(Array(hints.prefix(3))).fixedSize()
            FocusHintRow(Array(hints.prefix(1))).fixedSize()
            Color.clear.frame(width: 0, height: 0)
        }
    }

    public var body: some View {
        HStack(spacing: 14) {
            ForEach(hints) { hint in
                HStack(spacing: 5) {
                    KeyCap(hint.cap)
                    Text(hint.label).font(.system(size: 12)).foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)
                .accessibilityLabel("\(hint.label), key \(hint.cap)")
            }
            Spacer(minLength: 0)
        }
        .lineLimit(1)
    }
}

public struct FocusChip: View {
    let text: String
    let mono: Bool

    public init(_ text: String, mono: Bool = false) {
        self.text = text
        self.mono = mono
    }

    public var body: some View {
        Text(text)
            .font(.system(size: mono ? 10.5 : 12, design: mono ? .monospaced : .default))
            .foregroundStyle(.secondary)
            .lineLimit(1)
            .padding(.horizontal, mono ? 4 : 7)
            .frame(minHeight: mono ? 15 : 20)
            .background(RoundedRectangle(cornerRadius: mono ? 3 : 4).fill(.quaternary))
    }
}

// Keep each popover anchor and field alive across resizes. Only the middle group moves
// to a second line, where it can use the whole width for wrapping its controls.
struct SectionBarLayout: Layout {
    var trailing = false

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        layout(proposal.width, subviews).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, frame) in zip(subviews, layout(bounds.width, subviews).frames) {
            let origin = CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY)
            view.place(at: origin, proposal: ProposedViewSize(frame.size))
        }
    }

    private func layout(_ proposed: CGFloat?, _ views: Subviews) -> (size: CGSize, frames: [CGRect]) {
        let first = views[0].sizeThatFits(.unspecified)
        var controls = views[1].sizeThatFits(.unspecified)
        let last = views[2].sizeThatFits(.unspecified)
        let gap: CGFloat = 16
        let needed = first.width + gap + controls.width + gap + last.width
        let width = proposed ?? needed
        let wrap = needed > width
        if wrap {
            controls = views[1].sizeThatFits(ProposedViewSize(width: width, height: nil))
        }
        let row = max(first.height, last.height, wrap ? 0 : controls.height)
        let end = width - last.width
        let inline = trailing ? end - gap - controls.width : first.width + gap
        let middle = CGPoint(x: wrap ? 0 : inline, y: wrap ? row + 6 : (row - controls.height) / 2)
        return (
            CGSize(width: width, height: wrap ? middle.y + controls.height : row),
            [
                CGRect(origin: CGPoint(x: 0, y: (row - first.height) / 2), size: first),
                CGRect(origin: middle, size: controls),
                CGRect(origin: CGPoint(x: end, y: (row - last.height) / 2), size: last),
            ])
    }
}
