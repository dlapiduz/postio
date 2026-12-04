import AppKit

/// The inbox toolbar's item order, where a test can reach it: `.space` keeps sync and search off
/// one shared glass capsule (macOS 26+'s toolbar only groups items with nothing between them).
public enum MainToolbarLayout {
    public static let compose = NSToolbarItem.Identifier("postio.compose")
    public static let sections = NSToolbarItem.Identifier("postio.sections")
    public static let sync = NSToolbarItem.Identifier("postio.sync")
    public static let search = NSToolbarItem.Identifier("postio.search")

    public static let inboxItems: [NSToolbarItem.Identifier] = [
        compose, .flexibleSpace, sections, .flexibleSpace, sync, .space, search,
    ]
}
