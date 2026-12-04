import Observation
import PostioFFI
import SwiftUI

/// Every word is `postio_ui::proposal`'s; only the key spelling is decided here.
public struct ProposalWords: Equatable, Sendable {
    public struct Button: Equatable, Sendable {
        public let command: String
        public let label: String
        public let cap: String?
    }

    public struct Sender: Equatable, Sendable {
        public let address: String
        public let count: String
    }

    public struct Sample: Equatable, Sendable {
        public let from: String
        public let subject: String
        public let when: String
    }

    public struct Hint: Equatable, Sendable, Identifiable {
        public let cap: String
        public let label: String
        public var id: String { cap + label }
    }

    public let title: String
    public let subtitle: String
    public let count: String
    public let moved: String?
    public let range: String?
    public let senders: [Sender]
    public let samples: [Sample]
    public let warnings: [String]
    public let emptyTitle: String?
    public let emptyWhy: String?
    public let buttons: [Button]
    public let footer: [Hint]

    public init(_ view: ProposalReviewFfi) {
        title = view.title
        subtitle = view.subtitle
        count = view.count
        moved = view.moved
        range = view.range
        senders = view.senders.map { Sender(address: $0.address, count: $0.count) }
        samples = view.samples.map { Sample(from: $0.from, subject: $0.subject, when: $0.when) }
        warnings = view.warnings
        emptyTitle = view.empty?.title
        emptyWhy = view.empty?.why
        buttons = view.buttons.map {
            Button(command: $0.command, label: $0.label, cap: $0.key.flatMap(KeyCapSpelling.cap))
        }
        footer = view.footer.compactMap { hint in
            KeyCapSpelling.cap(hint.key).map { Hint(cap: $0, label: hint.label) }
        }
    }
}

/// The controller puts the review on its stack and takes it off, so the Mac reports neither.
@MainActor
@Observable
public final class ProposalModel {
    public enum Change: Equatable, Sendable {
        case open
        case redraw
        case close
        case waiting
    }

    public private(set) var words: ProposalWords?
    public private(set) var waiting: String?

    public var isOpen: Bool { words != nil }

    public init() {}

    @discardableResult
    public func apply(_ event: UiEvent) -> Change? {
        switch event {
        case let .focusProposalsWaiting(line):
            waiting = line
            return .waiting
        case let .focusProposalReview(view):
            guard let view else {
                guard words != nil else { return nil }
                words = nil
                return .close
            }
            let was = isOpen
            words = ProposalWords(view)
            return was ? .redraw : .open
        default:
            return nil
        }
    }
}

public struct ProposalPanel: View {
    let words: ProposalWords
    let run: (String) -> Void
    let dismiss: () -> Void

    public init(words: ProposalWords, run: @escaping (String) -> Void, dismiss: @escaping () -> Void) {
        self.words = words
        self.run = run
        self.dismiss = dismiss
    }

    public static let size = CGSize(width: 560, height: 680)

    public var body: some View {
        ZStack {
            Rectangle()
                .fill(Color.black.opacity(0.25))
                .contentShape(Rectangle())
                .onTapGesture(perform: dismiss)
                .accessibilityHidden(true)
            panel
                .frame(maxWidth: Self.size.width, maxHeight: Self.size.height)
                .padding(.horizontal, 24)
                .padding(.vertical, 18)
        }
    }

    private var panel: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 4) {
                Text(words.title).font(.system(size: 17, weight: .bold))
                Text(words.subtitle).font(.system(size: 12)).foregroundStyle(.secondary)
            }
            .padding(.bottom, 14)
            ScrollView(.vertical) {
                VStack(alignment: .leading, spacing: 12) {
                    headline
                    if let title = words.emptyTitle {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(title).font(.system(size: 14, weight: .semibold))
                            if let why = words.emptyWhy {
                                Text(why).font(.system(size: 12)).foregroundStyle(.secondary)
                            }
                        }
                    }
                    if !words.senders.isEmpty { senders }
                    if !words.samples.isEmpty { samples }
                    if !words.warnings.isEmpty { warnings }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            Divider().padding(.vertical, 12)
            buttons
            if !words.footer.isEmpty {
                HStack(spacing: 12) {
                    ForEach(words.footer) { hint in
                        HStack(spacing: 4) {
                            KeyCap(hint.cap)
                            Text(hint.label).font(.system(size: 11)).foregroundStyle(.secondary)
                        }
                    }
                }
                .padding(.top, 10)
            }
        }
        .padding(20)
        .background(RoundedRectangle(cornerRadius: 12).fill(.background))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.quaternary, lineWidth: 1))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(words.title)
    }

    private var headline: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(words.count).font(.system(size: 15, weight: .semibold).monospacedDigit())
            if let moved = words.moved {
                Text(moved).font(.system(size: 12)).foregroundStyle(.secondary)
            }
            if let range = words.range {
                Text(range).font(.system(size: 12).monospacedDigit()).foregroundStyle(.secondary)
            }
        }
    }

    private var senders: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(words.senders, id: \.address) { sender in
                HStack(spacing: 8) {
                    Text(sender.address).font(.system(size: 13)).lineLimit(1)
                    Spacer(minLength: 8)
                    Text(sender.count)
                        .font(.system(size: 12).monospacedDigit())
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private var samples: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(words.samples, id: \.subject) { sample in
                VStack(alignment: .leading, spacing: 2) {
                    Text(sample.subject).font(.system(size: 13, weight: .medium)).lineLimit(1)
                    Text("\(sample.from) · \(sample.when)")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
        }
    }

    private var warnings: some View {
        VStack(alignment: .leading, spacing: 4) {
            ForEach(words.warnings, id: \.self) { warning in
                HStack(spacing: 6) {
                    Image(systemName: "exclamationmark.triangle")
                        .font(.system(size: 11))
                        .foregroundStyle(.orange)
                    Text(warning).font(.system(size: 12))
                }
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var buttons: some View {
        HStack(spacing: 10) {
            ForEach(words.buttons, id: \.command) { button in
                SwiftUI.Button { run(button.command) } label: {
                    HStack(spacing: 5) {
                        Text(button.label)
                        if let cap = button.cap { KeyCap(cap) }
                    }
                }
                .buttonStyle(.bordered)
                .accessibilityLabel(button.label)
            }
        }
    }
}
