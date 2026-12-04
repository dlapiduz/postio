public enum ToolbarGlass {
    /// macOS 26+ toolbars draw a glass capsule behind each item: an item draws no background of its own.
    public static var isDrawn: Bool {
        if #available(macOS 26.0, *) { true } else { false }
    }
}
