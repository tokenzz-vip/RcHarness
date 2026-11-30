import SwiftUI

/// Shared semantic styles for settings pages and their custom editors.
/// Native control metrics, artwork calibration and scaled diagrams own their geometry;
/// these values describe repeated layout roles, not a mandatory grid for every number.
enum SettingsStyle {
    static let sidebarWidth: CGFloat = 108
    static let libraryWidth: CGFloat = 252
    static let pageHeaderHeight: CGFloat = 76
    static let pagePadding: CGFloat = 20
    static let panelPadding: CGFloat = 16
    static let controlPadding: CGFloat = 12
    static let compactControlPadding: CGFloat = 8
    static let panelRadius: CGFloat = 10
    static let controlRadius: CGFloat = 6
    /// Three-tier radius scale: use itemRadius for small inline items (tags, badges),
    /// controlRadius for fields / buttons, panelRadius for cards, sheetRadius for sheets.
    static let itemRadius: CGFloat = 4
    static let sheetRadius: CGFloat = 16
    static let panelInsets = EdgeInsets(top: panelPadding, leading: panelPadding,
                                       bottom: panelPadding, trailing: panelPadding)

    /// Gaps between related elements, control groups, panels and page sections.
    enum Spacing {
        static let inline: CGFloat = 8
        static let controls: CGFloat = 12
        static let groups: CGFloat = 16
        static let sections: CGFloat = 24
    }

    enum Typography {
        static let pageTitle = Font.system(size: 20, weight: .semibold)
        static let panelTitle = Font.system(size: 15, weight: .semibold)
        static let dialogTitle = Font.system(size: 18, weight: .semibold)
        static let bodySize: CGFloat = 13
        static let captionSize: CGFloat = 12   // bumped from 11 for readability
        static let smallSize: CGFloat = 11     // only for dense badges / counts
        static let body = Font.system(size: bodySize)
        static let listTitle = body.weight(.medium)
        static let caption = Font.system(size: captionSize)
        static let small = Font.system(size: smallSize)
    }

    static let panelBackground = Color.primary.opacity(0.022)
    /// Stronger surface for dark mode where 0.022 is imperceptible.
    static func panelBackground(in colorScheme: ColorScheme) -> Color {
        colorScheme == .dark ? Color.primary.opacity(0.07) : Color.primary.opacity(0.022)
    }
    static let buttonBackground = Color.primary.opacity(0.06)
    static let subtle = Color.primary.opacity(0.035)
    static let pageBackground = Color(nsColor: .controlBackgroundColor)
    static let workspaceDivider = Color.primary.opacity(0.10)
    /// Semantic warning/status color — used for disconnected state, never raw Color.orange.
    static let warningColor = Color.orange
    static func shortcutPopoverBackground(in colorScheme: ColorScheme) -> Color {
        Color(white: colorScheme == .dark ? 0.11 : 0.99)
    }
    static let switchOff = Color.primary.opacity(0.16)
    static func phrasePadKeyBackground(in colorScheme: ColorScheme) -> Color {
        Color.primary.opacity(colorScheme == .dark ? 0.12 : 0.115)
    }
    static func mappingTriggerLabel(in colorScheme: ColorScheme) -> Color {
        Color(white: colorScheme == .dark ? 0.72 : 89.0 / 255)
    }
    /// Shared by the window and the SwiftUI root so the two never disagree.
    static let minimumWindowSize = CGSize(width: 1020, height: 772)
}

