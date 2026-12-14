import Foundation
import PostioFFI
import SwiftUI

/// Parses and writes no TOML (ADR 0031): values come from `postio_config` and changes go back
/// through the `patch_*` edits, which rewrite what they own with `toml_edit` and leave the rest of
/// the file byte for byte. No OK, Cancel or staging copy: a change lands when made.
@MainActor
@Observable
public final class SettingsStore {
    /// `postio_config::paths` resolved it, so it is the one the rest of Postio reads.
    public let path: String

    public let sections: [SettingsSectionFfi]

    public var selected: String

    private var disk: String?
    public var fileReadable: Bool { disk != nil }
    public private(set) var unsaved = false
    public private(set) var text: String

    public private(set) var status: SettingsStatusFfi

    /// "The disk said no", distinct from an invalid file; a state names its reason.
    public private(set) var failure: String?

    public init(path: String) {
        self.path = path
        self.sections = settingsSections()
        self.selected = self.sections.first?.key ?? "accounts"
        self.text = ""
        self.status = settingsStatus(text: "")
        reload()
    }

    /// `nil` until known; the pane says it only while filtering is on.
    public var filteredToday: UInt32?

    /// `FocusCountsFfi.modelFilingStopped`, set by whoever reads the store's counts.
    public var modelFilingStopped = false

    /// Why filing by the model stopped, while its switch is on; `nil` otherwise.
    public var filingStopped: String? {
        settingsModelFilingNotice(text: text, stopped: modelFilingStopped)
    }

    /// `nil` disables the pane: showing defaults would draw settings that are not the user's, and
    /// saving would erase the file they opened the window to fix.
    public var filtering: FilteringPageFfi? {
        settingsFiltering(text: text, filteredToday: filteredToday)
    }

    public func applyFiltering(on: Bool) {
        write { try settingsPatchFiltering(text: $0, on: on) }
    }

    /// `nil` when the file will not parse.
    public var afterUnsubscribe: AfterUnsubscribeFfi? {
        settingsAfterUnsubscribe(text: text)
    }

    public func applyAfterUnsubscribe(delete: Bool) {
        write { try settingsPatchAfterUnsubscribe(text: $0, delete: delete) }
    }

    public func takeBack(_ undo: FilteringUndoFfi) {
        write { try settingsTakeBackFilter(text: $0, undo: undo) }
    }

    /// `nil` when the file will not parse; disabled as `filtering` is.
    public var composing: ComposingFfi? {
        settingsComposing(text: text)
    }

    public var syncing: SyncingFfi? {
        settingsSyncing(text: text)
    }

    /// `nil` when the file will not parse; empty when there are none.
    public var filters: [FilterFfi]? {
        settingsFilters(text: text)
    }

    /// `nil` when the file will not parse.
    public var model: ModelFfi? {
        settingsModel(text: text)
    }

    public func applyModel(_ model: ModelFfi) {
        write { try settingsPatchModel(text: $0, model: model) }
    }

    /// `nil` when the file will not parse.
    public var agentSharing: [SharedAgentAccountFfi]? {
        settingsAgentSharing(text: text)
    }

    /// Only `[mcp.accounts."<address>"]` is removed, from a fresh read of the file. Takes effect on
    /// the agent's next call; one already running finishes.
    public func revokeAgent(_ address: String) {
        write { try settingsPatchRevokeAgent(text: $0, address: address) }
    }

    public func revokeAllAgents() {
        write { try settingsPatchRevokeAllAgents(text: $0) }
    }

    public func sections(in group: GroupFfi) -> [SettingsSectionFfi] {
        sections.filter { $0.group == group }
    }

    public var current: SettingsSectionFfi? {
        sections.first { $0.key == selected }
    }

    /// When the file is good it names the table this pane writes and says the change is in effect;
    /// when not, the reason takes over, since naming a write that is not happening would mislead.
    public var footer: String {
        if let failure { return failure }
        guard status.valid else { return status.statusLine }
        if selected == "calendars" { return calendarsSettingsStoredIn() }
        // Accounts and privacy state do not live in this file, so a footer naming `config.toml`
        // would send someone to edit a file that does not describe them.
        guard let section = current else { return status.statusLine }
        return section.storedIn
    }

    public func reload() {
        do {
            text = try settingsLoad(path: path)
            disk = text
            status = settingsStatus(text: text)
            unsaved = false
            failure = nil
        } catch {
            disk = nil
            failure = Self.describe(error)
        }
    }

    /// Takes a mutation and re-reads the file first: `config.toml` is hand-edited, so patching a
    /// remembered copy would race `$EDITOR` and destroy what was added while the window sat open.
    public func applyComposing(_ change: (inout ComposingFfi) -> Void) {
        write { text in
            guard var next = settingsComposing(text: text) else { return nil }
            change(&next)
            return try settingsPatchComposing(text: text, composing: next)
        }
    }

    /// The only writer that is not a `patch_*`: this pane is the file (ADR 0031). Saves invalid
    /// TOML too, since it is a text editor over a file someone is part-way through fixing; the
    /// footer says what is wrong.
    public func write(text edited: String) {
        guard let disk else { return }
        text = edited
        status = settingsStatus(text: edited)
        do {
            try settingsSave(path: path, previous: disk, text: edited)
            self.disk = edited
            unsaved = false
            failure = nil
        } catch {
            unsaved = true
            failure = Self.describe(error)
        }
    }

    public func applySyncing(_ change: (inout SyncingFfi) -> Void) {
        write { text in
            guard var next = settingsSyncing(text: text) else { return nil }
            change(&next)
            return try settingsPatchSyncing(text: text, syncing: next)
        }
    }

    public func applyFilter(_ filter: FilterFfi) {
        write { try settingsPatchFilter(text: $0, filter: filter) }
    }

    public func removeFilter(_ key: String) {
        write { try settingsRemoveFilter(text: $0, key: key) }
    }

    public func addFilter(key: String, query: String) {
        write { try settingsAddFilter(text: $0, key: key, query: query) }
    }

    public func shortcuts(query: String) -> [ShortcutSectionFfi] {
        settingsShortcuts(text: text, query: query)
    }

    public func checkShortcut(command: String, binding: String) -> ShortcutVerdictFfi {
        settingsShortcutCheck(text: text, command: command, binding: binding)
    }

    public func assignShortcut(command: String, binding: String) {
        write { try settingsShortcutAssign(text: $0, command: command, binding: binding) }
    }

    public func resetShortcut(command: String) {
        write { try settingsShortcutReset(text: $0, command: command) }
    }

    public func resetAllShortcuts() {
        write { try settingsShortcutsResetAll(text: $0) }
    }

    private func write(_ patch: (String) throws -> String?) {
        // A click in a different pane must not discard unsaved edits in the file editor.
        guard !unsaved else { return }
        reload()
        guard let disk else { return }
        do {
            guard let updated = try patch(disk) else { return }
            try settingsSave(path: path, previous: disk, text: updated)
            reload()
        } catch {
            failure = Self.describe(error)
        }
    }

    private static func describe(_ error: Error) -> String {
        if case let SettingsError.Invalid(message) = error { return message }
        return error.localizedDescription
    }
}
