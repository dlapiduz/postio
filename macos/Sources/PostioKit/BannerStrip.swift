import PostioFFI
import SwiftUI

public struct BannerStripWords: Equatable, Sendable {
    public enum Tone: Equatable, Sendable {
        case plain
        case error
    }

    public struct Button: Equatable, Sendable {
        public let label: String
        public let command: String
        public let cap: String?
    }

    public let heading: String
    public let sentence: String
    public let button: Button?
    public let progress: Double?
    public let tone: Tone
    public let account: Int64?

    public init(_ banner: BannerFfi) {
        heading = banner.heading
        sentence = banner.sentence
        button = banner.button.map {
            Button(label: $0.label, command: $0.command, cap: KeyCapSpelling.cap($0.key))
        }
        progress = banner.progress.flatMap { progress in
            guard progress.total > 0 else { return nil }
            return min(1, Double(progress.done) / Double(progress.total))
        }
        tone = banner.error ? .error : .plain
        account = banner.account
    }
}

public struct BannerStrip: View {
    let words: BannerStripWords
    let run: (String) -> Void

    public init(words: BannerStripWords, run: @escaping (String) -> Void) {
        self.words = words
        self.run = run
    }

    public var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol)
                .font(.system(size: 16, weight: .medium))
                .foregroundStyle(words.tone == .error ? Color.red : Color.secondary)
                .accessibilityHidden(true)
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 12) { message }.fixedSize()
                VStack(alignment: .leading, spacing: 3) { message }
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            if let progress = words.progress {
                ProgressView(value: progress)
                    .progressViewStyle(.linear)
                    .frame(width: 150)
                    .accessibilityLabel("First sync")
            }
            if let button = words.button {
                Button { run(button.command) } label: {
                    HStack(spacing: 6) {
                        Text(button.label).fontWeight(.medium)
                        if let cap = button.cap { KeyCap(cap) }
                    }
                }
                .buttonStyle(.bordered)
                .fixedSize()
                .accessibilityLabel(button.cap.map { "\(button.label), key \($0)" } ?? button.label)
            }
        }
        .font(.system(size: 13))
        .padding(.vertical, 8)
        .padding(.horizontal, 20)
        .frame(maxWidth: .infinity, minHeight: 42)
        .background(words.tone == .error ? Color.red.opacity(0.08) : Color.primary.opacity(0.035))
        .overlay(alignment: .bottom) { Divider() }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(words.heading)
    }

    @ViewBuilder private var message: some View {
        Text(words.heading).fontWeight(.semibold)
        Text(words.sentence).foregroundStyle(.secondary)
    }

    private var symbol: String {
        if words.tone == .error { return "exclamationmark.triangle.fill" }
        return words.progress == nil ? "info.circle" : "arrow.triangle.2.circlepath"
    }
}
