import Foundation
import PostioFFI
import SwiftUI

/// The verbs are `postio_ui::focus_dialog::BULK`'s less Delete; the boundary does not export that
/// table, so this is its one Swift copy. Task appears only with a vault (C9).
public struct ActionBarWords: Equatable, Sendable {
    public struct Action: Equatable, Sendable {
        public let command: String
        public let label: String
        public let cap: String?
        public let isDefault: Bool
    }

    public struct Hint: Equatable, Sendable {
        public let command: String?
        public let caps: [String]
        public let label: String
    }

    public enum Command {
        public static let archive = "archive"
        public static let snooze = "snooze"
        public static let markRead = "toggle_read"
        public static let digest = "digest_rule"
        public static let task = "capture_task"
        public static let label = "add_label"
        public static let move = "move"
        public static let toggle = "toggle_selection"
        public static let extendDown = "extend_selection_down"
        public static let extendUp = "extend_selection_up"
        public static let clear = "back"
    }

    public let summary: String
    public let actions: [Action]
    public let hints: [Hint]

    public init(summary: String, actions: [Action], hints: [Hint]) {
        self.summary = summary
        self.actions = actions
        self.hints = hints
    }

    public init?(
        summary: String?, hasSelection: Bool, vault: Bool, binding: (String) -> String?
    ) {
        guard hasSelection, let summary else { return nil }
        self.summary = summary
        var verbs: [(String, String)] = [
            (Command.archive, "Archive"),
            (Command.snooze, "Snooze"),
            (Command.markRead, "Mark read"),
            (Command.digest, "Digest these\u{2026}"),
        ]
        if vault { verbs.append((Command.task, "Task")) }
        verbs += [(Command.label, "Label"), (Command.move, "Move")]
        actions = verbs.map { command, label in
            Action(
                command: command, label: label, cap: KeyCapSpelling.cap(binding(command)),
                isDefault: command == Command.archive)
        }
        let said: [([String], String)] = [
            ([Command.toggle], "toggle"),
            ([Command.extendDown, Command.extendUp], "extend"),
            ([Command.clear], "clear"),
        ]
        hints = said.compactMap { commands, label in
            let caps = commands.compactMap { KeyCapSpelling.cap(binding($0)) }
            guard !caps.isEmpty else { return nil }
            return Hint(command: commands.count == 1 ? commands.first : nil, caps: caps, label: label)
        }
    }
}

public struct ActionBar: View {
    let words: ActionBarWords
    let run: (String) -> Void

    public init(words: ActionBarWords, run: @escaping (String) -> Void) {
        self.words = words
        self.run = run
    }

    public static let height: CGFloat = 44

    public var body: some View {
        ViewThatFits(in: .horizontal) {
            row(showKeys: true, showHints: true)
            row(showKeys: true, showHints: false)
            row(showKeys: false, showHints: false)
        }
        .padding(.horizontal, 16)
        .frame(height: Self.height)
        .frame(maxWidth: .infinity)
        .background(.bar)
        .overlay(alignment: .top) { Divider() }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Selection actions")
    }

    private func row(showKeys: Bool, showHints: Bool) -> some View {
        HStack(spacing: 3) {
            Text(words.summary)
                .font(.system(size: 13, weight: .semibold).monospacedDigit())
                .lineLimit(1)
                .help(words.summary)
                .padding(.trailing, 10)
                .accessibilityAddTraits(.updatesFrequently)
            ForEach(words.actions, id: \.command) { action in
                let name = action.cap.map { "\(action.label), key \($0)" } ?? action.label
                Button { run(action.command) } label: {
                    HStack(spacing: 5) {
                        Text(action.label).fontWeight(action.isDefault ? .semibold : .medium)
                        if showKeys, let cap = action.cap { KeyCap(cap) }
                    }
                    .padding(.horizontal, 8)
                    .frame(height: 28)
                    .background(.quaternary.opacity(action.isDefault ? 1 : 0), in: .rect(cornerRadius: 6))
                    .contentShape(Rectangle())
                }
                .fixedSize()
                .help(name)
                .accessibilityLabel(name)
            }
            Spacer(minLength: 8)
            ForEach(words.hints.suffix(showHints ? words.hints.count : 1), id: \.label) { hint in
                if let command = hint.command {
                    Button { run(command) } label: { caption(hint) }
                } else {
                    caption(hint)
                }
            }
        }
        .font(.system(size: 13))
        .buttonStyle(ChromeButtonStyle())
    }

    private func caption(_ hint: ActionBarWords.Hint) -> some View {
        HStack(spacing: 4) {
            ForEach(hint.caps, id: \.self) { KeyCap($0) }
            Text(hint.label).font(.system(size: 12)).foregroundStyle(.secondary)
        }
        .fixedSize()
        .padding(.horizontal, 6)
        .frame(height: 28)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(hint.label), \(hint.caps.joined(separator: ", "))")
    }
}
