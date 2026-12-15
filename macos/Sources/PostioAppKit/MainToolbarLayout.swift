import AppKit
import PostioKit

/// The toolbars' item orders, where a test can reach them: a `.space` gives each control its own
/// glass capsule (macOS 26+'s toolbar groups items with nothing between them into one).
public enum MainToolbarLayout {
    public static let compose = NSToolbarItem.Identifier("postio.compose")
    public static let sections = NSToolbarItem.Identifier("postio.sections")
    public static let sync = NSToolbarItem.Identifier("postio.sync")
    public static let search = NSToolbarItem.Identifier("postio.search")
    public static let back = NSToolbarItem.Identifier("postio.results.back")
    public static let query = NSToolbarItem.Identifier("postio.results.query")
    public static let save = NSToolbarItem.Identifier("postio.results.save")

    public static let inboxItems: [NSToolbarItem.Identifier] = [
        compose, .flexibleSpace, sections, .flexibleSpace, sync, .space, search,
    ]
    public static let resultsItems: [NSToolbarItem.Identifier] = [back, .space, query, .space, save]

    static func widths(window: CGFloat) -> (search: CGFloat, status: CGFloat) {
        // Leave room for the window controls, Compose, the three sections and toolbar gaps.
        let room = window - 428
        let search = min(CommandBarGeometry.restingWidth, max(256, room - 116))
        return (search, room - search)
    }
}
