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

    // Use opaque surfaces so nested panels and the floating overview have the
    // same contrast as the main window.
    static let pageBackground = Color(nsColor: .settingsColor(light: 0xF7F7F7, dark: 0x1A1A1A))
    static let panelBackground = Color(nsColor: .settingsColor(light: 0xFFFFFF, dark: 0x262626))
    static let libraryBackground = Color(nsColor: .settingsColor(light: 0xF2F2F2, dark: 0x202020))
    static let secondaryText = Color(nsColor: .settingsColor(light: 0x5C5C5C, dark: 0xBDBDBD))
    static let buttonBackground = Color.primary.opacity(0.075)
    static let subtle = Color.primary.opacity(0.045)
    static let workspaceDivider = Color.primary.opacity(0.12)
    private static let successGreen = NSColor(srgbRed: 53 / 255, green: 199 / 255, blue: 89 / 255, alpha: 1)
    private static let highContrastGreen = NSColor.settingsColor(light: 0x17663F, dark: 0x83DCA5)
    static func successColor(increasedContrast: Bool) -> NSColor {
        increasedContrast ? highContrastGreen : successGreen
    }
    static let lightSuccessBadgeFill = Color(.sRGB, red: 229 / 255, green: 244 / 255, blue: 231 / 255)
    static let warningColor = Color(nsColor: .settingsColor(light: 0x8B4A08, dark: 0xFFBE72))
    static let errorColor = Color(nsColor: .settingsColor(light: 0xAE3040, dark: 0xFF9697))
    static func shortcutPopoverBackground(in colorScheme: ColorScheme) -> Color {
        Color(white: colorScheme == .dark ? 0.11 : 0.99)
    }
    static let switchOff = Color.primary.opacity(0.16)
    static func phrasePadKeyBackground(in colorScheme: ColorScheme) -> Color {
        Color.primary.opacity(colorScheme == .dark ? 0.12 : 0.115)
    }
    /// Shared by the window and the SwiftUI root so the two never disagree.
    static let minimumWindowSize = CGSize(width: 1020, height: 772)
}

extension EnvironmentValues {
    var settingsSuccessColor: Color {
        Color(nsColor: SettingsStyle.successColor(increasedContrast: colorSchemeContrast == .increased))
    }
}

