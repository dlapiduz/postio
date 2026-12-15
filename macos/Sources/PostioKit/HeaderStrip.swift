import Foundation
import PostioFFI
import SwiftUI

public struct HeaderStripWords: Equatable, Sendable {
    public enum Command {
        public static let folders = "go_to_folders"
        public static let hasAction = "toggle_has_action"
        public static let filtered = "go_to_filtered"
        public static let digestRules = "go_to_digest_rules"
        public static let proposals = "go_to_proposals"
    }

    public let place: String
    public let placeCap: String?
    public let counts: String?
    public let hasAction: String
    public let hasActionCap: String?
    public let hasActionOn: Bool
    public let filtered: String?
    public let filteredCap: String?
    public let digestRules: String?
    public let digestRulesCap: String?
    public let proposals: String?
    public let proposalsCap: String?

    public init(
        strip: FocusStripFfi?, place: String = "Inbox", hasActionOn: Bool,
        proposals: String? = nil, binding: (String) -> String?
    ) {
        self.place = place
        placeCap = KeyCapSpelling.cap(binding(Command.folders))
        counts = strip?.counts
        hasAction = strip?.hasAction ?? "Has action"
        hasActionCap = KeyCapSpelling.cap(binding(Command.hasAction))
        self.hasActionOn = hasActionOn
        filtered = strip?.filteredToday
        filteredCap = KeyCapSpelling.cap(binding(Command.filtered))
        digestRules = strip?.digestRules
        digestRulesCap = KeyCapSpelling.cap(binding(Command.digestRules))
        self.proposals = proposals
        proposalsCap = KeyCapSpelling.cap(binding(Command.proposals))
    }
}

/// `placeAnchor` is drawn behind Inbox ▾: the AppKit layer puts a view there for the folders
/// popover to hang from, which this target cannot name.
/// Semantic colours only; the accent is the toggle's, and only while it is on.
public struct HeaderStrip<PlaceAnchor: View>: View {
    let words: HeaderStripWords
    let run: (String) -> Void
    let placeAnchor: PlaceAnchor

    public init(words: HeaderStripWords, placeAnchor: PlaceAnchor, run: @escaping (String) -> Void) {
        self.words = words
        self.placeAnchor = placeAnchor
        self.run = run
    }

    public var body: some View {
        HStack(spacing: 8) {
            Button { run(HeaderStripWords.Command.folders) } label: {
                HStack(spacing: 7) {
                    Text(words.place).font(.system(size: 19, weight: .semibold))
                    Image(systemName: "chevron.down")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(.secondary)
                    if let cap = words.placeCap { KeyCap(cap) }
                }
                .padding(.horizontal, 6)
                .frame(height: 30)
                .contentShape(Rectangle())
            }
            .background(placeAnchor)
            .help(words.place)
            .accessibilityLabel("\(words.place), folders")
            if let counts = words.counts {
                Text(counts).foregroundStyle(.secondary)
            }
            Spacer(minLength: 4)
            Button { run(HeaderStripWords.Command.hasAction) } label: {
                HStack(spacing: 5) {
                    Image(systemName: words.hasActionOn ? "bolt.fill" : "bolt")
                    Text(words.hasAction).fontWeight(.medium)
                    if let cap = words.hasActionCap { KeyCap(cap) }
                }
                .padding(.horizontal, 8)
                .frame(height: 27)
                .background(
                    words.hasActionOn ? Color.accentColor.opacity(0.14) : Color.primary.opacity(0.06),
                    in: .rect(cornerRadius: 6)
                )
                .overlay {
                    if words.hasActionOn {
                        RoundedRectangle(cornerRadius: 6).strokeBorder(.tint, lineWidth: 1)
                    }
                }
            }
            .fixedSize()
            .accessibilityAddTraits(words.hasActionOn ? .isSelected : [])
            if let filtered = words.filtered {
                link(filtered, words.filteredCap, HeaderStripWords.Command.filtered)
            }
            if let proposals = words.proposals {
                link(proposals, words.proposalsCap, HeaderStripWords.Command.proposals)
            }
            if let rules = words.digestRules {
                link(rules, words.digestRulesCap, HeaderStripWords.Command.digestRules)
            }
        }
        .font(.system(size: 13).monospacedDigit())
        .lineLimit(1)
        .buttonStyle(ChromeButtonStyle())
        .padding(.horizontal, 14)
        .frame(height: 42)
        .background(.bar)
        .overlay(alignment: .bottom) { Divider() }
    }

    private func link(_ label: String, _ cap: String?, _ command: String) -> some View {
        Button { run(command) } label: {
            HStack(spacing: 5) {
                Text(label)
                if let cap { KeyCap(cap) }
            }
            .foregroundStyle(.secondary)
            .padding(.horizontal, 4)
            .frame(height: 28)
            .contentShape(Rectangle())
        }
        .help(cap.map { "\(label)  \($0)" } ?? label)
    }
}

extension HeaderStrip where PlaceAnchor == EmptyView {
    public init(words: HeaderStripWords, run: @escaping (String) -> Void) {
        self.init(words: words, placeAnchor: EmptyView(), run: run)
    }
}
